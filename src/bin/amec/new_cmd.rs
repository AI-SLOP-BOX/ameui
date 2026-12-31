use ame_ui::atomic_file::atomic_write;
use std::{env, fs, path::PathBuf};

use super::usage;

pub(super) fn new_project(arguments: Vec<String>) -> Result<(), String> {
    let Some(name) = arguments.first() else {
        return Err(usage());
    };
    if matches!(name.as_str(), "--help" | "-h") {
        println!("{}", usage());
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
        match arguments[index].as_str() {
            "--android" if !android && !ios && !web => android = true,
            "--ios" if !ios && !android && !web => ios = true,
            "--web" if !web && !android && !ios => web = true,
            "--output" if index + 1 < arguments.len() => {
                output = arguments[index + 1].clone().into();
                index += 1;
            }
            "--capability" if index + 1 < arguments.len() => {
                capabilities.push(arguments[index + 1].clone());
                index += 1;
            }
            "--package" if index + 1 < arguments.len() => {
                package_override = Some(arguments[index + 1].clone());
                index += 1;
            }
            "--display-name" if index + 1 < arguments.len() => {
                display_name_override = Some(arguments[index + 1].clone());
                index += 1;
            }
            "--version-name" if index + 1 < arguments.len() => {
                version_name = arguments[index + 1].clone();
                index += 1;
            }
            "--version-code" if index + 1 < arguments.len() => {
                let raw = &arguments[index + 1];
                version_code = raw.parse::<u32>().ok().filter(|v| *v >= 1).ok_or_else(|| {
                    format!("invalid --version-code `{raw}`; expected integer >= 1")
                })?;
                index += 1;
            }
            _ => return Err(usage()),
        }
        index += 1;
    }
    if !android && !ios && !web {
        return Err("choose a target with `--android`, `--ios`, or `--web`".to_owned());
    }
    let permissions = android_permissions_for_capabilities(&capabilities)?;

    let current_dir = env::current_dir().map_err(|error| error.to_string())?;
    if output.is_relative() {
        output = current_dir.join(output);
    }
    if output.exists() {
        return Err(format!("{} already exists", output.display()));
    }
    let parent = output.parent().ok_or_else(usage)?;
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

    let ame_ui_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .map_err(|error| format!("could not locate Ame UI source: {error}"))?;
    let ame_ui_path =
        serde_json::to_string(&strip_windows_verbatim_prefix(&ame_ui_path).replace('\\', "/"))
            .map_err(|error| error.to_string())?;

    if ios {
        return scaffold_ios_project(
            name,
            &output,
            &temp,
            &package_override.unwrap_or_else(|| {
                format!("dev.ameui.{}", name.to_ascii_lowercase().replace('-', "_"))
            }),
            &display_name_override.unwrap_or_else(|| name.to_owned()),
            &version_name,
            version_code,
            &ame_ui_path,
        );
    }
    let slug = name.to_ascii_lowercase().replace('-', "_");
    let package = package_override.unwrap_or_else(|| format!("dev.ameui.{slug}"));
    let display_name = display_name_override.unwrap_or_else(|| name.to_owned());
    let library = format!("ame_{slug}");

    if web {
        return scaffold_web_project(name, &output, &temp, &display_name);
    }

    let files = [
        (
            "ame.toml",
            include_str!("../../../examples/android_native_activity/ame.toml"),
        ),
        (
            "README.md",
            include_str!("../../../examples/android_native_activity/README.md"),
        ),
        (
            "settings.gradle.kts",
            include_str!("../../../examples/android_native_activity/settings.gradle.kts"),
        ),
        (
            "build.gradle.kts",
            include_str!("../../../examples/android_native_activity/build.gradle.kts"),
        ),
        (
            "gradle.properties",
            include_str!("../../../examples/android_native_activity/gradle.properties"),
        ),
        (
            "gradle/wrapper/gradle-wrapper.properties",
            include_str!(
                "../../../examples/android_native_activity/gradle/wrapper/gradle-wrapper.properties"
            ),
        ),
        (
            "gradle/wrapper/gradle-wrapper.jar.sha256",
            include_str!(
                "../../../examples/android_native_activity/gradle/wrapper/gradle-wrapper.jar.sha256"
            ),
        ),
        (
            "gradlew",
            include_str!("../../../examples/android_native_activity/gradlew"),
        ),
        (
            "gradlew.bat",
            include_str!("../../../examples/android_native_activity/gradlew.bat"),
        ),
        (
            "app/build.gradle.kts",
            include_str!("../../../examples/android_native_activity/app/build.gradle.kts"),
        ),
        (
            "app/src/main/AndroidManifest.xml",
            include_str!(
                "../../../examples/android_native_activity/app/src/main/AndroidManifest.xml"
            ),
        ),
        // Keep this as a template file: Cargo excludes nested package roots
        // from published crates, but `amec new` must embed the manifest.
        (
            "rust/Cargo.toml",
            include_str!("../../../examples/android_native_activity/rust/Cargo.toml.template"),
        ),
        (
            "rust/src/lib.rs",
            include_str!("../../../examples/android_native_activity/rust/src/lib.rs"),
        ),
        (
            "rust/src/main.ame",
            include_str!("../../../examples/android_native_activity/rust/src/main.ame"),
        ),
    ];
    fs::create_dir(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    let result = (|| {
        for (relative, template) in files {
            let destination = temp.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            let contents = template
                .replace("AmeAndroidStarter", name)
                .replace("dev.ameui.starter", &package)
                .replace("ame_android_starter", &library)
                .replace("ame-android-starter", &slug.replace('_', "-"))
                .replace("path = \"../../..\"", &format!("path = {ame_ui_path}"))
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
                .replace("app Starter {", &format!("app {name} {{"));
            let contents = if relative == "app/src/main/AndroidManifest.xml" {
                inject_manifest_permissions(&contents, &permissions)
            } else {
                contents
            };
            fs::write(&destination, contents)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        fs::write(
            temp.join("gradle/wrapper/gradle-wrapper.jar"),
            include_bytes!(
                "../../../examples/android_native_activity/gradle/wrapper/gradle-wrapper.jar"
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

pub(super) fn format_file(path: &str, check_only: bool) -> Result<(), String> {
    let source = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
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
#[allow(dead_code)]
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
#[allow(dead_code)]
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
mod capability_permission_tests {
    use super::*;

    #[test]
    fn maps_opt_in_capabilities_and_deduplicates() {
        let caps = vec![
            "network".to_string(),
            "internet".to_string(),
            "camera".to_string(),
        ];
        assert_eq!(
            android_permissions_for_capabilities(&caps).unwrap(),
            vec!["android.permission.INTERNET", "android.permission.CAMERA"]
        );
        assert!(
            android_permissions_for_capabilities(&[])
                .unwrap()
                .is_empty()
        );
        assert!(android_permissions_for_capabilities(&["bogus".to_string()]).is_err());
    }

    #[test]
    fn injects_permissions_before_application_tag() {
        let manifest = "<manifest>\n    <application android:label=\"App\">\n    </application>\n</manifest>\n";
        let perms = vec!["android.permission.INTERNET"];
        let updated = inject_manifest_permissions(manifest, &perms);
        assert!(
            updated.contains("<uses-permission android:name=\"android.permission.INTERNET\" />")
        );
        assert!(updated.find("uses-permission").unwrap() < updated.find("<application").unwrap());
        assert_eq!(inject_manifest_permissions(&updated, &perms), updated);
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
    ame_ui_path: &str,
) -> Result<(), String> {
    let info_plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n  <key>CFBundleExecutable</key><string>{name}</string>\n  <key>CFBundleIdentifier</key><string>{bundle_id}</string>\n  <key>CFBundleName</key><string>{display_name}</string>\n  <key>CFBundleDisplayName</key><string>{display_name}</string>\n  <key>CFBundlePackageType</key><string>APPL</string>\n  <key>CFBundleShortVersionString</key><string>{version_name}</string>\n  <key>CFBundleVersion</key><string>{build_number}</string>\n  <key>UILaunchScreen</key><dict/>\n  <key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>\n</dict></plist>\n"
    );
    let main_ame = format!(
        "app {name} {{\n  window {{ title: \"{display_name}\" size: 390, 844 }}\n  view {{ Text(\"Hello from AmeUI on iOS\") }}\n}}\n"
    );
    let slug = name.to_ascii_lowercase().replace('-', "_");
    let cargo = include_str!("../../../examples/ios_app/rust/Cargo.toml.template")
        .replace(
            "ame-ios-starter",
            &format!("ame-ios-{}", slug.replace('_', "-")),
        )
        .replace("ame_ios_starter", &format!("ame_ios_{slug}"))
        .replace("path = \"../../..\"", &format!("path = {ame_ui_path}"));
    let readme = format!(
        "# {name} (iOS)\n\nGenerated by `amec new --ios`.\n- Bundle ID: `{bundle_id}`\n- Version: `{version_name} ({build_number})`\n\n## Files\n\n- `ame.toml` + `rust/src/main.ame` — the embedded Ame program.\n- `rust/src/lib.rs` — host entry point registering the iOS adapters and running the program.\n- `rust/Cargo.toml` — crate manifest pointing at the Ame UI checkout used to generate this project.\n- `ios/Info.plist` — app manifest with bundle id, launch screen, and supported orientations.\n\n## Build\n\n```sh\nrustup target add aarch64-apple-ios aarch64-apple-ios-sim\ncargo build --manifest-path rust/Cargo.toml --target aarch64-apple-ios --release\n```\n\nLink the produced static library from an Xcode app target; see `docs/ios.md` in the Ame UI checkout.\n"
    );
    let files = [
        ("ame.toml", "[language]\nedition = \"2026\"\n".to_owned()),
        ("README.md", readme),
        ("ios/Info.plist", info_plist),
        ("rust/Cargo.toml", cargo),
        (
            "rust/src/lib.rs",
            include_str!("../../../examples/ios_app/rust/src/lib.rs").to_owned(),
        ),
        ("rust/src/main.ame", main_ame),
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
    output: &std::path::Path,
    temp: &std::path::Path,
    display_name: &str,
) -> Result<(), String> {
    let main_ame = format!(
        "app {name} {{\n  window {{\n    title: \"{display_name}\"\n    size: 480, 240\n    min_size: 240, 160\n  }}\n\n  view {{\n    VStack(spacing: 12) {{\n      Title(\"{display_name}\")\n      Text(\"Running in the browser through the AmeUI wasm host.\")\n    }}\n  }}\n}}\n"
    );
    let index_html =
        include_str!("../../../examples/web_starter/web/index.html").replace("AmeWebStarter", name);
    let readme =
        include_str!("../../../examples/web_starter/README.md").replace("AmeWebStarter", name);
    let files = [
        (
            "ame.toml",
            include_str!("../../../examples/web_starter/ame.toml").to_owned(),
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

/// Recursively copies project image/font resources from `src_dir` into `dst_dir` (#1294).
#[allow(dead_code)]
pub(crate) fn copy_asset_resources(
    src_dir: &std::path::Path,
    dst_dir: &std::path::Path,
) -> Result<usize, String> {
    if !src_dir.is_dir() {
        return Err(format!("assets directory not found: {}", src_dir.display()));
    }
    fs::create_dir_all(dst_dir).map_err(|e| format!("{}: {e}", dst_dir.display()))?;
    let mut copied = 0usize;
    for entry in fs::read_dir(src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let target = dst_dir.join(entry.file_name());
        if path.is_dir() {
            copied += copy_asset_resources(&path, &target)?;
        } else if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "svg" | "ttf" | "otf" | "woff" | "woff2"
            ) {
                fs::copy(&path, &target)
                    .map_err(|e| format!("{} -> {}: {e}", path.display(), target.display()))?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod asset_bundling_tests {
    use super::*;

    #[test]
    fn copies_supported_image_and_font_assets_only() {
        let base = std::env::temp_dir().join(format!("amec_assets_{}", std::process::id()));
        let src = base.join("src");
        let dst = base.join("dst");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(src.join("fonts")).unwrap();
        fs::write(src.join("logo.png"), b"png").unwrap();
        fs::write(src.join("fonts/inter.ttf"), b"ttf").unwrap();
        fs::write(src.join("ignore.txt"), b"txt").unwrap();

        let count = copy_asset_resources(&src, &dst).unwrap();
        assert_eq!(count, 2);
        assert!(dst.join("logo.png").is_file());
        assert!(dst.join("fonts/inter.ttf").is_file());
        assert!(!dst.join("ignore.txt").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
