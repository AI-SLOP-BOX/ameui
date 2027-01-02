use ame_ui::atomic_file::atomic_write;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub(super) fn new_usage() -> &'static str {
    "usage: amec new NAME --android|--ios|--web [options]\n\nScaffolds a starter project for the selected target.\n\n  --android               Android NativeActivity project (Gradle + Rust crate)\n  --ios                   iOS app project (Info.plist + Rust crate)\n  --web                   browser/WASM starter project\n  --output DIR            destination directory (default: NAME)\n  --capability NAME       add an Android permission (network, camera, microphone,\n                          location, notifications, biometrics); repeatable\n  --package ID            Android package / iOS bundle identifier\n  --display-name NAME     user-visible app name\n  --version-name V        Android versionName / iOS short version (default 1.0)\n  --version-code N        Android versionCode / iOS build number (default 1)\n  --help, -h              show this help"
}

pub(super) fn new_project(arguments: Vec<String>) -> Result<(), String> {
    let Some(name) = arguments.first() else {
        return Err(new_usage().to_owned());
    };
    if matches!(name.as_str(), "--help" | "-h") {
        println!("{}", new_usage());
        return Ok(());
    }
    if !valid_project_name(name) {
        return Err(format!(
            "invalid project name `{name}`; use ASCII letters, digits, `_` or `-`, starting with a letter"
        ));
    }

    let mut output = PathBuf::from(name);
    let mut android = false;
    let mut ios = false;
    let mut web = false;
    let mut capabilities: Vec<String> = Vec::new();
    let mut package_override: Option<String> = None;
    let mut display_name_override: Option<String> = None;
    let mut version_name = "1.0".to_owned();
    let mut version_code: u32 = 1;
    let mut index = 1;
    while index < arguments.len() {
        let flag = arguments[index].as_str();
        let take_value = |expectation: &str| -> Result<String, String> {
            let value =
                crate::require_option_value(arguments.get(index + 1).cloned(), flag, expectation)?;
            Ok(value)
        };
        match flag {
            "--android" if !android && !ios && !web => android = true,
            "--ios" if !ios && !android && !web => ios = true,
            "--web" if !web && !android && !ios => web = true,
            "--output" => {
                output = take_value("a directory path")?.into();
                index += 1;
            }
            "--capability" => {
                capabilities.push(take_value("a capability name")?);
                index += 1;
            }
            "--package" => {
                package_override = Some(take_value("a package identifier")?);
                index += 1;
            }
            "--display-name" => {
                display_name_override = Some(take_value("a display name")?);
                index += 1;
            }
            "--version-name" => {
                version_name = take_value("a version name")?;
                index += 1;
            }
            "--help" | "-h" => {
                println!("{}", new_usage());
                return Ok(());
            }
            "--version-code" => {
                let raw = take_value("an integer >= 1")?;
                version_code = raw.parse::<u32>().ok().filter(|v| *v >= 1).ok_or_else(|| {
                    format!("invalid --version-code `{raw}`; expected integer >= 1")
                })?;
                index += 1;
            }
            _ => return Err(new_usage().to_owned()),
        }
        index += 1;
    }
    if !android && !ios && !web {
        return Err("choose a target with `--android`, `--ios`, or `--web`".to_owned());
    }
    if !android && !capabilities.is_empty() {
        return Err("--capability is only supported for --android projects".to_owned());
    }
    if let Some(package) = &package_override
        && !valid_package_id(package)
    {
        return Err(format!(
            "invalid --package `{package}`; use dot-separated ASCII identifier segments starting with a letter"
        ));
    }
    if let Some(display) = &display_name_override
        && !valid_display_name(display)
    {
        return Err(format!(
            "invalid --display-name `{display}`; names must be non-empty and cannot contain quotes, backslashes, `<`, `>`, `&`, or control characters"
        ));
    }
    if !valid_version_name(&version_name) {
        return Err(format!(
            "invalid --version-name `{version_name}`; use ASCII letters, digits, `.`, `-`, `_`, or `+`"
        ));
    }
    let permissions = android_permissions_for_capabilities(&capabilities)?;

    let current_dir = env::current_dir().map_err(|error| error.to_string())?;
    if output.is_relative() {
        output = current_dir.join(output);
    }
    if output.exists() {
        return Err(format!("{} already exists", output.display()));
    }
    let parent = output.parent().ok_or_else(|| new_usage().to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let temp = output.with_file_name(format!(
        ".{}.amec-{}-tmp",
        output
            .file_name()
            .and_then(|part| part.to_str())
            .unwrap_or("app"),
        std::process::id()
    ));
    if temp.exists() {
        return Err(format!("{} already exists", temp.display()));
    }

    let app_ident = name.replace('-', "_");

    if web {
        let display_name = display_name_override.unwrap_or_else(|| name.to_owned());
        return scaffold_web_project(name, &app_ident, &output, &temp, &display_name);
    }

    let ame_ui_dependency =
        ame_ui_dependency_line(resolve_ame_ui_path().as_deref(), env!("CARGO_PKG_VERSION"))?;

    if ios {
        return scaffold_ios_project(
            name,
            &output,
            &temp,
            &package_override.unwrap_or_else(|| {
                format!("dev.ameui.{}", name.to_ascii_lowercase().replace('_', "-"))
            }),
            &display_name_override.unwrap_or_else(|| name.to_owned()),
            &version_name,
            version_code,
            &ame_ui_dependency,
        );
    }
    let slug = name.to_ascii_lowercase().replace('-', "_");
    let package = package_override.unwrap_or_else(|| format!("dev.ameui.{slug}"));
    let display_name = display_name_override.unwrap_or_else(|| name.to_owned());
    let library = format!("ame_{slug}");

    let files = [
        (
            "ame.toml",
            include_str!("../../templates/android_native_activity/ame.toml"),
        ),
        (
            "README.md",
            include_str!("../../templates/android_native_activity/README.md"),
        ),
        (
            "settings.gradle.kts",
            include_str!("../../templates/android_native_activity/settings.gradle.kts"),
        ),
        (
            "build.gradle.kts",
            include_str!("../../templates/android_native_activity/build.gradle.kts"),
        ),
        (
            "gradle.properties",
            include_str!("../../templates/android_native_activity/gradle.properties"),
        ),
        (
            "gradle/wrapper/gradle-wrapper.properties",
            include_str!(
                "../../templates/android_native_activity/gradle/wrapper/gradle-wrapper.properties"
            ),
        ),
        (
            "gradle/wrapper/gradle-wrapper.jar.sha256",
            include_str!(
                "../../templates/android_native_activity/gradle/wrapper/gradle-wrapper.jar.sha256"
            ),
        ),
        (
            "gradlew",
            include_str!("../../templates/android_native_activity/gradlew"),
        ),
        (
            "gradlew.bat",
            include_str!("../../templates/android_native_activity/gradlew.bat"),
        ),
        (
            "app/build.gradle.kts",
            include_str!("../../templates/android_native_activity/app/build.gradle.kts"),
        ),
        (
            "app/src/main/AndroidManifest.xml",
            include_str!(
                "../../templates/android_native_activity/app/src/main/AndroidManifest.xml"
            ),
        ),
        // Keep this as a template file: Cargo excludes nested package roots
        // from published crates, but `amec new` must embed the manifest.
        (
            "rust/Cargo.toml",
            include_str!("../../templates/android_native_activity/rust/Cargo.toml.template"),
        ),
        (
            "rust/src/lib.rs",
            include_str!("../../templates/android_native_activity/rust/src/lib.rs"),
        ),
        (
            "rust/src/main.ame",
            include_str!("../../templates/android_native_activity/rust/src/main.ame"),
        ),
    ];
    fs::create_dir(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    let kotlin_package_path = package.replace('.', "/");
    let kotlin_jni_package = package.replace('.', "_");
    let render_template = |template: &str| {
        template
            .replace("AmeAndroidStarter", name)
            .replace("dev.ameui.starter", &package)
            .replace("dev/ameui/starter", &kotlin_package_path)
            .replace("dev_ameui_starter", &kotlin_jni_package)
            .replace("ame_android_starter", &library)
            .replace("ame-android-starter", &slug.replace('_', "-"))
            .replace("ame-ui = { path = \"../../..\" }", &ame_ui_dependency)
            .replace(
                "Android NativeActivity starter",
                &format!("{name} Android app"),
            )
            .replace(
                "android:label=\"Ame UI\"",
                &format!("android:label=\"{display_name}\""),
            )
            .replace("versionCode = 1", &format!("versionCode = {version_code}"))
            .replace(
                "versionName = \"1.0\"",
                &format!("versionName = \"{version_name}\""),
            )
            .replace("Ame UI Android", name)
            .replace("app Starter {", &format!("app {app_ident} {{"))
            .replace(
                "[`docs/mobile-smoke-tests.md`](../../docs/mobile-smoke-tests.md)",
                "`docs/mobile-smoke-tests.md` in the Ame UI checkout",
            )
            .replace(
                "The checked-in Rust manifest is stored as `rust/Cargo.toml.template` because\nthe Ame UI crate excludes nested package roots when it is published. Gradle\ncopies it to `rust/Cargo.toml` before building. The template references the Ame\nUI source at `../../..`. Projects generated by `amec new` point at the source\ncheckout from which `amec` was run; change that path dependency to a published\n`ame-ui` version before moving the generated project to another machine or\nsharing it.",
                "The Rust manifest is `rust/Cargo.toml` and points at the Ame UI source\ncheckout from which `amec` was built; change that path dependency to a published\n`ame-ui` version before moving the generated project to another machine or\nsharing it.",
            )
    };
    let result = (|| {
        for (relative, template) in files {
            let destination = temp.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            let contents = render_template(template);
            let contents = if relative == "app/src/main/AndroidManifest.xml" {
                inject_manifest_permissions(&contents, &permissions)
            } else if relative == "README.md" {
                format!(
                    "{contents}\n\n## Opt-in Kotlin adapters\n\nZero-extra-dependency `ui.ame` adapters are scaffolded under `app/src/main/java/ui/ame/`. Adapters that require third-party Gradle dependencies stay opt-in in the Ame UI checkout under `kotlin/android/` (`AmeFoldable.kt` — `androidx.window`, `AmeSplashScreen.kt` — `androidx.core:core-splashscreen`) and `kotlin/mobile/ame/` (`AmeInAppReview.kt` — Play Review, `AmePasskeys.kt` — AndroidX Credentials, `AmePlayBilling.kt` — Play Billing, `AmeVideoPlayer.kt` — Media3). Copy the ones you enable and add their dependencies to `app/build.gradle.kts`.\n"
                )
            } else {
                contents
            };
            fs::write(&destination, contents)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        let kotlin_directory = temp.join("app/src/main/java").join(&kotlin_package_path);
        fs::create_dir_all(&kotlin_directory)
            .map_err(|error| format!("{}: {error}", kotlin_directory.display()))?;
        for (file_name, template) in [
            (
                "AmeHostBridge.kt",
                include_str!(
                    "../../templates/android_native_activity/app/src/main/java/dev/ameui/starter/AmeHostBridge.kt"
                ),
            ),
            (
                "AmeImeOverlay.kt",
                include_str!(
                    "../../templates/android_native_activity/app/src/main/java/dev/ameui/starter/AmeImeOverlay.kt"
                ),
            ),
            (
                "AmeOptionalStarters.kt",
                include_str!(
                    "../../templates/android_native_activity/app/src/main/java/dev/ameui/starter/AmeOptionalStarters.kt"
                ),
            ),
            (
                "MainActivity.kt",
                include_str!(
                    "../../templates/android_native_activity/app/src/main/java/dev/ameui/starter/MainActivity.kt"
                ),
            ),
        ] {
            let destination = kotlin_directory.join(file_name);
            fs::write(&destination, render_template(template))
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        let adapter_directory = temp.join("app/src/main/java/ui/ame");
        fs::create_dir_all(&adapter_directory)
            .map_err(|error| format!("{}: {error}", adapter_directory.display()))?;
        for (file_name, template) in [
            (
                "AmeAudioRoute.kt",
                include_str!("../../templates/kotlin/android/AmeAudioRoute.kt"),
            ),
            (
                "AmeBackgroundTasks.kt",
                include_str!("../../templates/kotlin/android/AmeBackgroundTasks.kt"),
            ),
            (
                "AmeBarcodeScanner.kt",
                include_str!("../../templates/kotlin/android/AmeBarcodeScanner.kt"),
            ),
            (
                "AmeHomeWidget.kt",
                include_str!("../../templates/kotlin/android/AmeHomeWidget.kt"),
            ),
            (
                "AmeKeystoreStore.kt",
                include_str!("../../templates/kotlin/android/AmeKeystoreStore.kt"),
            ),
            (
                "AmeMediaSession.kt",
                include_str!("../../templates/kotlin/android/AmeMediaSession.kt"),
            ),
            (
                "AmePiP.kt",
                include_str!("../../templates/kotlin/android/AmePiP.kt"),
            ),
            (
                "AmePushNotifications.kt",
                include_str!("../../templates/kotlin/android/AmePushNotifications.kt"),
            ),
            (
                "AmeShareIntent.kt",
                include_str!("../../templates/kotlin/android/AmeShareIntent.kt"),
            ),
            (
                "AmeTextToSpeech.kt",
                include_str!("../../templates/kotlin/android/AmeTextToSpeech.kt"),
            ),
        ] {
            let destination = adapter_directory.join(file_name);
            fs::write(&destination, template)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        let mobile_adapter_directory = adapter_directory.join("mobile");
        fs::create_dir_all(&mobile_adapter_directory)
            .map_err(|error| format!("{}: {error}", mobile_adapter_directory.display()))?;
        for (file_name, template) in [
            (
                "AmeDeviceSensors.kt",
                include_str!("../../templates/kotlin/mobile/ame/AmeDeviceSensors.kt"),
            ),
            (
                "AmeSpeechRecognition.kt",
                include_str!("../../templates/kotlin/mobile/ame/AmeSpeechRecognition.kt"),
            ),
        ] {
            let destination = mobile_adapter_directory.join(file_name);
            fs::write(&destination, template)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        fs::write(
            temp.join("gradle/wrapper/gradle-wrapper.jar"),
            include_bytes!(
                "../../templates/android_native_activity/gradle/wrapper/gradle-wrapper.jar"
            ),
        )
        .map_err(|error| format!("{}: {error}", temp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let gradlew = temp.join("gradlew");
            let mut permissions = fs::metadata(&gradlew)
                .map_err(|error| format!("{}: {error}", gradlew.display()))?
                .permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&gradlew, permissions)
                .map_err(|error| format!("{}: {error}", gradlew.display()))?;
        }
        fs::rename(&temp, &output).map_err(|error| format!("{}: {error}", output.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result?;
    println!("Created Android project at {}", output.display());
    println!("Open it in Android Studio; see README.md for SDK and NDK setup.");
    Ok(())
}

pub(super) fn valid_project_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic())
        && chars.all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

pub(super) fn valid_package_id(id: &str) -> bool {
    if id.len() > 128 {
        return false;
    }
    let mut segments = id.split('.');
    let mut count = 0usize;
    for segment in segments.by_ref() {
        let mut bytes = segment.bytes();
        let Some(first) = bytes.next() else {
            return false;
        };
        if !first.is_ascii_alphabetic()
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return false;
        }
        count += 1;
    }
    count >= 2
}

pub(super) fn valid_display_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 128
        && !name.chars().any(|character| {
            character.is_control() || matches!(character, '"' | '\\' | '<' | '>' | '&')
        })
}

pub(super) fn valid_version_name(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

pub(super) fn format_file(path: &str, check_only: bool) -> Result<(), String> {
    let source = crate::io_guard::read_text_bounded(
        std::path::Path::new(path),
        crate::io_guard::MAX_TEXT_BYTES,
    )?;
    let formatted = ame_ui::lang::format_source(&source);
    if check_only {
        if formatted == source {
            println!("{path}: formatted");
            Ok(())
        } else {
            Err(format!("{path}: needs formatting; run `amec fmt {path}`"))
        }
    } else if formatted == source {
        println!("{path}: already formatted");
        Ok(())
    } else {
        atomic_write(std::path::Path::new(path), formatted.as_bytes())
            .map_err(|error| format!("{path}: {error}"))?;
        println!("{path}: formatted");
        Ok(())
    }
}

fn strip_windows_verbatim_prefix(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text.into_owned()
    }
}

#[cfg(test)]
mod tests {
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
            strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\server\share\ameui"))
                .replace('\\', "/"),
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
}

/// Maps explicit opt-in project capabilities to Android `<uses-permission>` names (#1372).
/// Returns an error for unknown capability identifiers so typos never silently drop declarations.
pub(crate) fn android_permissions_for_capabilities(
    capabilities: &[String],
) -> Result<Vec<&'static str>, String> {
    let mut permissions: Vec<&'static str> = Vec::new();
    for raw in capabilities {
        let cap = raw.trim().to_ascii_lowercase();
        let perm = match cap.as_str() {
            "network" | "internet" => "android.permission.INTERNET",
            "camera" => "android.permission.CAMERA",
            "microphone" | "audio_record" => "android.permission.RECORD_AUDIO",
            "location" => "android.permission.ACCESS_FINE_LOCATION",
            "notifications" => "android.permission.POST_NOTIFICATIONS",
            "biometrics" => "android.permission.USE_BIOMETRIC",
            other => {
                return Err(format!(
                    "unknown Android capability `{other}`; supported: network, camera, microphone, location, notifications, biometrics"
                ));
            }
        };
        if !permissions.contains(&perm) {
            permissions.push(perm);
        }
    }
    Ok(permissions)
}

/// Inserts `<uses-permission>` declarations into an `AndroidManifest.xml` string before `<application` (#1372).
pub(crate) fn inject_manifest_permissions(manifest: &str, permissions: &[&str]) -> String {
    if permissions.is_empty() {
        return manifest.to_string();
    }
    let mut block = String::new();
    for perm in permissions {
        let line = format!("    <uses-permission android:name=\"{perm}\" />\n");
        if !manifest.contains(perm) {
            block.push_str(&line);
        }
    }
    if block.is_empty() {
        return manifest.to_string();
    }
    if let Some(idx) = manifest.find("<application") {
        let mut out = String::with_capacity(manifest.len() + block.len());
        out.push_str(&manifest[..idx]);
        out.push_str(&block);
        out.push_str(&manifest[idx..]);
        out
    } else {
        format!("{manifest}\n{block}")
    }
}

#[cfg(test)]
#[path = "new_cmd/capability_permission_tests.rs"]
mod capability_permission_tests;

fn resolve_ame_ui_path() -> Option<PathBuf> {
    let from_env = std::env::var_os("AME_UI_PATH").map(PathBuf::from);
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    from_env
        .into_iter()
        .chain(from_manifest.ancestors().map(Path::to_path_buf))
        .filter_map(|path| path.canonicalize().ok())
        .find(|path| is_ame_ui_crate(path))
}

fn is_ame_ui_crate(path: &Path) -> bool {
    fs::read_to_string(path.join("Cargo.toml")).is_ok_and(|manifest| {
        manifest
            .lines()
            .any(|line| line.trim() == "name = \"ame-ui\"")
    })
}

fn ame_ui_dependency_line(
    resolved: Option<&std::path::Path>,
    version: &str,
) -> Result<String, String> {
    match resolved {
        Some(path) => {
            let rendered =
                serde_json::to_string(&strip_windows_verbatim_prefix(path).replace('\\', "/"))
                    .map_err(|error| error.to_string())?;
            Ok(format!("ame-ui = {{ path = {rendered} }}"))
        }
        None => Ok(format!("ame-ui = \"{version}\"")),
    }
}

fn scaffold_ios_project(
    name: &str,
    output: &std::path::Path,
    temp: &std::path::Path,
    bundle_id: &str,
    display_name: &str,
    version_name: &str,
    build_number: u32,
    ame_ui_dependency: &str,
) -> Result<(), String> {
    let info_plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n  <key>CFBundleExecutable</key><string>{name}</string>\n  <key>CFBundleIdentifier</key><string>{bundle_id}</string>\n  <key>CFBundleName</key><string>{display_name}</string>\n  <key>CFBundleDisplayName</key><string>{display_name}</string>\n  <key>CFBundlePackageType</key><string>APPL</string>\n  <key>CFBundleShortVersionString</key><string>{version_name}</string>\n  <key>CFBundleVersion</key><string>{build_number}</string>\n  <key>UILaunchScreen</key><dict/>\n  <key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>\n</dict></plist>\n"
    );
    let app_ident = name.replace('-', "_");
    let main_ame = format!(
        "app {app_ident} {{\n  window {{ title: \"{display_name}\" size: 390, 844 }}\n  view {{ Text(\"Hello from AmeUI on iOS\") }}\n}}\n"
    );
    let slug = name.to_ascii_lowercase().replace('-', "_");
    let cargo = include_str!("../../templates/ios_app/rust/Cargo.toml.template")
        .replace(
            "ame-ios-starter",
            &format!("ame-ios-{}", slug.replace('_', "-")),
        )
        .replace("ame_ios_starter", &format!("ame_ios_{slug}"))
        .replace("ame-ui = { path = \"../../..\" }", ame_ui_dependency);
    let readme = format!(
        "# {name} (iOS)\n\nGenerated by `amec new --ios`.\n- Bundle ID: `{bundle_id}`\n- Version: `{version_name} ({build_number})`\n\n## Files\n\n- `ame.toml` + `rust/src/main.ame` — the embedded Ame program.\n- `rust/src/lib.rs` — host entry point registering the iOS adapters and running the program.\n- `rust/Cargo.toml` — crate manifest pointing at the Ame UI checkout used to generate this project.\n- `ios/Info.plist` — app manifest with bundle id, launch screen, and supported orientations.\n- `ios/AmeHostBridge.swift` — Swift host bridge with scene lifecycle, status bar, and permission callbacks. Add it to your Xcode app target; optional SwiftPM adapters are exposed by `swift/Package.swift` (products `AmeHost` and `AmeMobile`).\n\n## Build\n\n```sh\nrustup target add aarch64-apple-ios aarch64-apple-ios-sim\ncargo build --manifest-path rust/Cargo.toml --target aarch64-apple-ios --release\n```\n\nLink the produced static library from an Xcode app target alongside `ios/AmeHostBridge.swift`; see `docs/ios.md` in the Ame UI checkout.\n"
    );
    let files = [
        ("ame.toml", "[language]\nedition = \"2026\"\n".to_owned()),
        ("README.md", readme),
        ("ios/Info.plist", info_plist),
        ("rust/Cargo.toml", cargo),
        (
            "rust/src/lib.rs",
            include_str!("../../templates/ios_app/rust/src/lib.rs").to_owned(),
        ),
        ("rust/src/main.ame", main_ame),
        (
            "ios/AmeHostBridge.swift",
            include_str!("../../templates/ios_app/swift/AmeHostBridge.swift").to_owned(),
        ),
    ];
    fs::create_dir(temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    let result = (|| {
        for (relative, contents) in files {
            let destination = temp.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            fs::write(&destination, contents)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        fs::rename(temp, output).map_err(|error| format!("{}: {error}", output.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(temp);
    }
    result?;
    println!("Created iOS project at {}", output.display());
    Ok(())
}

fn scaffold_web_project(
    name: &str,
    app_ident: &str,
    output: &std::path::Path,
    temp: &std::path::Path,
    display_name: &str,
) -> Result<(), String> {
    let main_ame = format!(
        "app {app_ident} {{\n  window {{\n    title: \"{display_name}\"\n    size: 480, 240\n    min_size: 240, 160\n  }}\n\n  view {{\n    VStack(spacing: 12) {{\n      Title(\"{display_name}\")\n      Text(\"Running in the browser through the AmeUI wasm host.\")\n    }}\n  }}\n}}\n"
    );
    let index_html =
        include_str!("../../templates/web_starter/web/index.html").replace("AmeWebStarter", name);
    let readme =
        include_str!("../../templates/web_starter/README.md").replace("AmeWebStarter", name);
    let files = [
        (
            "ame.toml",
            include_str!("../../templates/web_starter/ame.toml").to_owned(),
        ),
        ("README.md", readme),
        ("web/index.html", index_html),
        ("web/main.ame", main_ame),
    ];
    fs::create_dir(temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    let result = (|| {
        for (relative, contents) in files {
            let destination = temp.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            fs::write(&destination, contents)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        fs::rename(temp, output).map_err(|error| format!("{}: {error}", output.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(temp);
    }
    result?;
    println!("Created Web project at {}", output.display());
    println!("Build web/pkg from an AmeUI checkout, then serve web/; see README.md.");
    Ok(())
}
