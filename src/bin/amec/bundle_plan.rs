//! Platform packaging/signing plan generation for `amec bundle` (#2660).
//!
//! Pure planning helpers plus manifest writers for macOS, Windows, Linux,
//! Android, and iOS. Commands are emitted for the host toolchains
//! (`codesign`, `notarytool`, `hdiutil`, `signtool`, `appimagetool`,
//! `apksigner`, `jarsigner`, `xcodebuild`, ...) and never shell-interpolated.

use ame_ui::atomic_file::atomic_write;
use serde_json::json;
use std::fs;
use std::path::Path;

/// Supported bundle/packaging target platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BundlePlatform {
    #[default]
    Desktop,
    Macos,
    Windows,
    Linux,
    Android,
    Ios,
}

impl BundlePlatform {
    /// Parses a `--platform` CLI value.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "desktop" => Ok(Self::Desktop),
            "macos" | "mac" | "osx" => Ok(Self::Macos),
            "windows" | "win" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            other => Err(format!(
                "unknown bundle platform `{other}`; use desktop, macos, windows, linux, android, or ios"
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }
}

/// Options controlling `amec bundle` output.
#[derive(Clone, Debug, Default)]
pub struct BundleOptions {
    pub platform: BundlePlatform,
    pub dry_run: bool,
    pub version: String,
    pub bundle_id: Option<String>,
    pub sign_identity: Option<String>,
}

impl BundleOptions {
    #[must_use]
    pub fn new(platform: BundlePlatform) -> Self {
        Self {
            platform,
            ..Self::default()
        }
    }
}

/// One packaging/signing command in a platform plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackagingStep {
    pub name: String,
    pub command: Vec<String>,
    pub description: String,
}

/// Generated packaging artifacts and commands for a platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackagingPlan {
    pub platform: String,
    pub artifacts: Vec<String>,
    pub steps: Vec<PackagingStep>,
}

impl PackagingPlan {
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "platform": self.platform,
            "artifacts": self.artifacts,
            "steps": self.steps.iter().map(|step| json!({
                "name": step.name,
                "command": step.command,
                "description": step.description,
            })).collect::<Vec<_>>(),
        })
    }
}

pub(super) fn sanitize_identifier(app_name: &str) -> String {
    let cleaned: String = app_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "ameui-app".to_string()
    } else {
        trimmed.to_string()
    }
}

fn step(name: &str, description: &str, command: &[&str]) -> PackagingStep {
    PackagingStep {
        name: name.to_string(),
        description: description.to_string(),
        command: command.iter().map(|part| (*part).to_string()).collect(),
    }
}

/// Builds the deterministic packaging/signing plan for `platform`.
#[must_use]
pub fn build_packaging_plan(
    platform: BundlePlatform,
    app_name: &str,
    version: &str,
    out_dir: &str,
    sign_identity: Option<&str>,
) -> PackagingPlan {
    let app = sanitize_identifier(app_name);
    let identity = sign_identity.unwrap_or("-");
    let (artifacts, steps) = match platform {
        BundlePlatform::Desktop => (
            vec!["manifest.json".into(), "README.txt".into()],
            Vec::new(),
        ),
        BundlePlatform::Macos => (
            vec![
                format!("{app}.app"),
                format!("{app}.dmg"),
                format!("{app}.app/Contents/Info.plist"),
                format!("{app}.entitlements"),
            ],
            vec![
                step(
                    "codesign-app",
                    "Ad-hoc or identity-sign the generated .app bundle",
                    &[
                        "codesign",
                        "--force",
                        "--deep",
                        "--options",
                        "runtime",
                        "--sign",
                        identity,
                        &format!("{out_dir}/{app}.app"),
                    ],
                ),
                step(
                    "build-dmg",
                    "Create a compressed DMG distribution image",
                    &[
                        "hdiutil",
                        "create",
                        "-volname",
                        &app,
                        "-srcfolder",
                        &format!("{out_dir}/{app}.app"),
                        "-ov",
                        "-format",
                        "UDZO",
                        &format!("{out_dir}/{app}.dmg"),
                    ],
                ),
                step(
                    "notarize",
                    "Submit the DMG to Apple notarytool and wait for acceptance",
                    &[
                        "xcrun",
                        "notarytool",
                        "submit",
                        &format!("{out_dir}/{app}.dmg"),
                        "--keychain-profile",
                        "ameui-notary",
                        "--wait",
                    ],
                ),
            ],
        ),
        BundlePlatform::Windows => (
            vec![
                format!("{app}.msi"),
                format!("{app}.msix"),
                format!("{app}.wxs"),
                format!("{app}.appxmanifest"),
            ],
            vec![
                step(
                    "build-msi",
                    "Build a WiX MSI installer",
                    &["wix", "build", "-o", &format!("{out_dir}/{app}.msi"), &format!("{out_dir}/{app}.wxs")],
                ),
                step(
                    "build-msix",
                    "Package an MSIX app package",
                    &[
                        "makeappx",
                        "pack",
                        "/d",
                        out_dir,
                        "/p",
                        &format!("{out_dir}/{app}.msix"),
                    ],
                ),
                step(
                    "sign",
                    "Authenticode-sign installers with signtool",
                    &[
                        "signtool",
                        "sign",
                        "/fd",
                        "SHA256",
                        "/tr",
                        "http://timestamp.digicert.com",
                        "/td",
                        "SHA256",
                        &format!("{out_dir}/{app}.msi"),
                    ],
                ),
            ],
        ),
        BundlePlatform::Linux => (
            vec![
                format!("{app}.AppImage"),
                format!("{app}_amd64.deb"),
                format!("{app}.flatpak.json"),
                format!("{app}.desktop"),
            ],
            vec![
                step(
                    "build-deb",
                    "Build a Debian package from the staged AppDir",
                    &["dpkg-deb", "--build", &format!("{out_dir}/deb-root"), &format!("{out_dir}/{app}_amd64.deb")],
                ),
                step(
                    "build-appimage",
                    "Bundle the staged AppDir into an AppImage",
                    &["appimagetool", &format!("{out_dir}/AppDir"), &format!("{out_dir}/{app}.AppImage")],
                ),
                step(
                    "build-flatpak",
                    "Build a Flatpak using the generated manifest",
                    &["flatpak-builder", "--force-clean", &format!("{out_dir}/flatpak-build"), &format!("{out_dir}/{app}.flatpak.json")],
                ),
            ],
        ),
        BundlePlatform::Android => (
            vec![format!("{app}.apk"), format!("{app}.aab"), "build.gradle.kts".into()],
            vec![
                step(
                    "gradle-assemble",
                    "Build release APK and AAB artifacts",
                    &["gradle", "assembleRelease", "bundleRelease"],
                ),
                step(
                    "sign-apk",
                    "Sign the release APK with apksigner",
                    &[
                        "apksigner",
                        "sign",
                        "--ks",
                        "release.keystore",
                        &format!("{out_dir}/{app}.apk"),
                    ],
                ),
                step(
                    "sign-aab",
                    "Sign the release AAB with jarsigner",
                    &[
                        "jarsigner",
                        "-keystore",
                        "release.keystore",
                        &format!("{out_dir}/{app}.aab"),
                        "upload",
                    ],
                ),
            ],
        ),
        BundlePlatform::Ios => (
            vec![
                format!("{app}.ipa"),
                format!("build/{app}.xcarchive"),
                "ExportOptions.plist".into(),
            ],
            vec![
                step(
                    "xcode-archive",
                    "Archive the iOS app with Xcode",
                    &[
                        "xcodebuild",
                        "-scheme",
                        &app,
                        "-configuration",
                        "Release",
                        "-archivePath",
                        &format!("{out_dir}/build/{app}.xcarchive"),
                        "archive",
                    ],
                ),
                step(
                    "export-ipa",
                    "Export the signed IPA from the archive",
                    &[
                        "xcodebuild",
                        "-exportArchive",
                        "-archivePath",
                        &format!("{out_dir}/build/{app}.xcarchive"),
                        "-exportOptionsPlist",
                        &format!("{out_dir}/ExportOptions.plist"),
                        "-exportPath",
                        out_dir,
                    ],
                ),
                step(
                    "codesign-verify",
                    "Verify the IPA signature",
                    &["codesign", "--verify", "--deep", "--strict", &format!("{out_dir}/{app}.ipa")],
                ),
            ],
        ),
    };
    let _ = version;
    PackagingPlan {
        platform: platform.as_str().to_string(),
        artifacts,
        steps,
    }
}

fn write_relative(out: &Path, relative: &str, contents: &[u8]) -> Result<(), String> {
    let dest = out.join(relative);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    atomic_write(&dest, contents).map_err(|error| format!("{}: {error}", dest.display()))
}

pub(super) fn write_platform_manifests(
    out: &Path,
    platform: BundlePlatform,
    app_name: &str,
    bundle_id: &str,
    version: &str,
) -> Result<Vec<String>, String> {
    let app = sanitize_identifier(app_name);
    let mut written = Vec::new();
    match platform {
        BundlePlatform::Desktop => {}
        BundlePlatform::Macos => {
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleIdentifier</key>\n  <string>{bundle_id}</string>\n  <key>CFBundleName</key>\n  <string>{app_name}</string>\n  <key>CFBundleShortVersionString</key>\n  <string>{version}</string>\n  <key>CFBundleExecutable</key>\n  <string>{app}</string>\n  <key>NSSupportsLiveActivities</key>\n  <true/>\n</dict>\n</plist>\n"
            );
            write_relative(out, &format!("{app}.app/Contents/Info.plist"), plist.as_bytes())?;
            let entitlements = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>com.apple.security.cs.allow-jit</key>\n  <true/>\n</dict>\n</plist>\n";
            write_relative(out, &format!("{app}.entitlements"), entitlements.as_bytes())?;
            written.push(format!("{app}.app/Contents/Info.plist"));
            written.push(format!("{app}.entitlements"));
        }
        BundlePlatform::Windows => {
            let wxs = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Wix xmlns=\"http://wixtoolset.org/schemas/v4/wxs\">\n  <Package Name=\"{app_name}\" Manufacturer=\"AmeUI\" Version=\"{version}\" UpgradeCode=\"00000000-0000-0000-0000-000000000000\">\n    <MajorUpgrade DowngradeErrorMessage=\"A newer version is already installed.\" />\n  </Package>\n</Wix>\n"
            );
            write_relative(out, &format!("{app}.wxs"), wxs.as_bytes())?;
            let manifest = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Package xmlns=\"http://schemas.microsoft.com/appx/manifest/foundation/windows10\" xmlns:uap=\"http://schemas.microsoft.com/appx/manifest/uap/windows10\">\n  <Identity Name=\"{bundle_id}\" Publisher=\"CN=AmeUI\" Version=\"{version}.0\" />\n  <Properties><DisplayName>{app_name}</DisplayName><PublisherDisplayName>AmeUI</PublisherDisplayName></Properties>\n</Package>\n"
            );
            write_relative(out, &format!("{app}.appxmanifest"), manifest.as_bytes())?;
            written.push(format!("{app}.wxs"));
            written.push(format!("{app}.appxmanifest"));
        }
        BundlePlatform::Linux => {
            let desktop = format!(
                "[Desktop Entry]\nType=Application\nName={app_name}\nExec={app}\nIcon={app}\nCategories=Utility;\n"
            );
            write_relative(out, &format!("{app}.desktop"), desktop.as_bytes())?;
            let flatpak = format!(
                "{{\n  \"app-id\": \"{bundle_id}\",\n  \"runtime\": \"org.freedesktop.Platform/x86_64/24.08\",\n  \"sdk\": \"org.freedesktop.Sdk/x86_64/24.08\",\n  \"command\": \"{app}\",\n  \"finish-args\": [\"--share=ipc\", \"--socket=wayland\", \"--socket=x11\"],\n  \"modules\": []\n}}\n"
            );
            write_relative(out, &format!("{app}.flatpak.json"), flatpak.as_bytes())?;
            written.push(format!("{app}.desktop"));
            written.push(format!("{app}.flatpak.json"));
        }
        BundlePlatform::Android => {
            let gradle = format!(
                "android {{\n    namespace = \"{bundle_id}\"\n    defaultConfig {{\n        applicationId = \"{bundle_id}\"\n        versionName = \"{version}\"\n    }}\n}}\n"
            );
            write_relative(out, "build.gradle.kts", gradle.as_bytes())?;
            written.push("build.gradle.kts".to_string());
        }
        BundlePlatform::Ios => {
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleIdentifier</key>\n  <string>{bundle_id}</string>\n  <key>CFBundleShortVersionString</key>\n  <string>{version}</string>\n  <key>NSSupportsLiveActivities</key>\n  <true/>\n</dict>\n</plist>\n"
            );
            write_relative(out, &format!("{app}.Info.plist"), plist.as_bytes())?;
            let export = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>method</key>\n  <string>app-store-connect</string>\n  <key>signingStyle</key>\n  <string>automatic</string>\n</dict>\n</plist>\n"
            );
            write_relative(out, "ExportOptions.plist", export.as_bytes())?;
            written.push(format!("{app}.Info.plist"));
            written.push("ExportOptions.plist".to_string());
        }
    }
    Ok(written)
}

/// Compile (and thereby validate) `source_path`, then write a bundle into
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bundle_platforms_and_rejects_unknown() {
        assert_eq!(BundlePlatform::parse("macOS").unwrap(), BundlePlatform::Macos);
        assert_eq!(BundlePlatform::parse("win").unwrap(), BundlePlatform::Windows);
        assert_eq!(BundlePlatform::parse("linux").unwrap(), BundlePlatform::Linux);
        assert_eq!(BundlePlatform::parse("android").unwrap(), BundlePlatform::Android);
        assert_eq!(BundlePlatform::parse("ios").unwrap(), BundlePlatform::Ios);
        assert_eq!(BundlePlatform::parse("desktop").unwrap(), BundlePlatform::Desktop);
        assert!(BundlePlatform::parse("solaris").is_err());
    }

    #[test]
    fn packaging_plans_cover_each_platform_toolchain() {
        let mac = build_packaging_plan(BundlePlatform::Macos, "My App", "1.0.0", "out", Some("Developer ID"));
        assert!(mac.artifacts.iter().any(|a| a.ends_with(".dmg")));
        assert!(mac.steps.iter().any(|s| s.name == "codesign-app"));
        assert!(mac.steps.iter().any(|s| s.name == "notarize"));
        assert!(mac.steps.iter().flat_map(|s| &s.command).any(|c| c == "notarytool"));
        assert!(mac.steps.iter().flat_map(|s| &s.command).any(|c| c == "Developer ID"));

        let win = build_packaging_plan(BundlePlatform::Windows, "My App", "1.0.0", "out", None);
        assert!(win.artifacts.iter().any(|a| a.ends_with(".msi")));
        assert!(win.artifacts.iter().any(|a| a.ends_with(".msix")));
        assert!(win.steps.iter().any(|s| s.name == "sign"));
        assert!(win.steps.iter().flat_map(|s| &s.command).any(|c| c == "signtool"));

        let linux = build_packaging_plan(BundlePlatform::Linux, "My App", "1.0.0", "out", None);
        assert!(linux.artifacts.iter().any(|a| a.ends_with(".AppImage")));
        assert!(linux.artifacts.iter().any(|a| a.ends_with(".deb")));
        assert!(linux.artifacts.iter().any(|a| a.ends_with(".flatpak.json")));

        let android = build_packaging_plan(BundlePlatform::Android, "My App", "1.0.0", "out", None);
        assert!(android.artifacts.iter().any(|a| a.ends_with(".apk")));
        assert!(android.artifacts.iter().any(|a| a.ends_with(".aab")));
        assert!(android.steps.iter().flat_map(|s| &s.command).any(|c| c == "apksigner"));

        let ios = build_packaging_plan(BundlePlatform::Ios, "My App", "1.0.0", "out", None);
        assert!(ios.artifacts.iter().any(|a| a.ends_with(".ipa")));
        assert!(ios.steps.iter().flat_map(|s| &s.command).any(|c| c == "xcodebuild"));
        assert!(ios.steps.iter().any(|s| s.name == "codesign-verify"));
    }
}
