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
    pub allow_jit: bool,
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
                    &[
                        "wix",
                        "build",
                        "-o",
                        &format!("{out_dir}/{app}.msi"),
                        &format!("{out_dir}/{app}.wxs"),
                    ],
                ),
                step(
                    "build-msix",
                    "Package an MSIX app package",
                    &[
                        "makeappx",
                        "pack",
                        "/d",
                        &format!("{out_dir}/msix-stage"),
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
                    &[
                        "dpkg-deb",
                        "--build",
                        &format!("{out_dir}/deb-root"),
                        &format!("{out_dir}/{app}_amd64.deb"),
                    ],
                ),
                step(
                    "build-appimage",
                    "Bundle the staged AppDir into an AppImage",
                    &[
                        "appimagetool",
                        &format!("{out_dir}/AppDir"),
                        &format!("{out_dir}/{app}.AppImage"),
                    ],
                ),
                step(
                    "build-flatpak",
                    "Build a Flatpak using the generated manifest",
                    &[
                        "flatpak-builder",
                        "--force-clean",
                        &format!("{out_dir}/flatpak-build"),
                        &format!("{out_dir}/{app}.flatpak.json"),
                    ],
                ),
            ],
        ),
        BundlePlatform::Android => (
            vec![
                format!("{app}.apk"),
                format!("{app}.aab"),
                "build.gradle.kts".into(),
            ],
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
                    &[
                        "codesign",
                        "--verify",
                        "--deep",
                        "--strict",
                        &format!("{out_dir}/{app}.ipa"),
                    ],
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
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    atomic_write(&dest, contents).map_err(|error| format!("{}: {error}", dest.display()))
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn kotlin_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}

/// Deterministic UUID (version 5 layout) derived from a bundle identifier.
fn upgrade_code(bundle_id: &str) -> String {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let fold = |seed: u64, bytes: &mut dyn Iterator<Item = u8>| {
        bytes.fold(seed, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
        })
    };
    let mut forward = bundle_id.bytes();
    let first = fold(FNV_OFFSET, &mut forward);
    let mut reverse = bundle_id.bytes().rev();
    let second = fold(FNV_OFFSET ^ 0x9e37_79b9_7f4a_7c15, &mut reverse);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&first.to_be_bytes());
    bytes[8..].copy_from_slice(&second.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn normalize_msix_version(version: &str) -> Result<String, String> {
    let core = version.split(['-', '+']).next().unwrap_or(version).trim();
    if core.is_empty() {
        return Err("MSIX version cannot be empty".to_owned());
    }
    let mut parts = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!(
                "invalid MSIX version `{version}`; expected up to four numeric components"
            ));
        }
        let value: u16 = part.parse().map_err(|_| {
            format!("invalid MSIX version `{version}`; each component must be 0..=65535")
        })?;
        parts.push(value.to_string());
    }
    if parts.is_empty() || parts.len() > 4 {
        return Err(format!(
            "invalid MSIX version `{version}`; expected up to four numeric components"
        ));
    }
    while parts.len() < 4 {
        parts.push("0".to_owned());
    }
    Ok(parts.join("."))
}

pub(super) fn write_platform_manifests(
    out: &Path,
    platform: BundlePlatform,
    app_name: &str,
    bundle_id: &str,
    version: &str,
    macos_allow_jit: bool,
) -> Result<Vec<String>, String> {
    let app = sanitize_identifier(app_name);
    let app_name_xml = xml_escape(app_name);
    let bundle_id_xml = xml_escape(bundle_id);
    let version_xml = xml_escape(version);
    let mut written = Vec::new();
    match platform {
        BundlePlatform::Desktop => {}
        BundlePlatform::Macos => {
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleIdentifier</key>\n  <string>{bundle_id_xml}</string>\n  <key>CFBundleName</key>\n  <string>{app_name_xml}</string>\n  <key>CFBundleShortVersionString</key>\n  <string>{version_xml}</string>\n  <key>CFBundleExecutable</key>\n  <string>{app}</string>\n  <key>NSSupportsLiveActivities</key>\n  <true/>\n</dict>\n</plist>\n"
            );
            write_relative(
                out,
                &format!("{app}.app/Contents/Info.plist"),
                plist.as_bytes(),
            )?;
            let entitlements = if macos_allow_jit {
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>com.apple.security.cs.allow-jit</key>\n  <true/>\n</dict>\n</plist>\n"
            } else {
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict/>\n</plist>\n"
            };
            write_relative(out, &format!("{app}.entitlements"), entitlements.as_bytes())?;
            written.push(format!("{app}.app/Contents/Info.plist"));
            written.push(format!("{app}.entitlements"));
        }
        BundlePlatform::Windows => {
            let wxs = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Wix xmlns=\"http://wixtoolset.org/schemas/v4/wxs\">\n  <Package Name=\"{app_name_xml}\" Manufacturer=\"AmeUI\" Version=\"{version_xml}\" UpgradeCode=\"{}\">\n    <MajorUpgrade DowngradeErrorMessage=\"A newer version is already installed.\" />\n  </Package>\n</Wix>\n",
                upgrade_code(bundle_id)
            );
            write_relative(out, &format!("{app}.wxs"), wxs.as_bytes())?;
            let msix_version = normalize_msix_version(version)?;
            let manifest = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Package xmlns=\"http://schemas.microsoft.com/appx/manifest/foundation/windows10\" xmlns:uap=\"http://schemas.microsoft.com/appx/manifest/uap/windows10\">\n  <Identity Name=\"{bundle_id_xml}\" Publisher=\"CN=AmeUI\" Version=\"{msix_version}\" />\n  <Properties><DisplayName>{app_name_xml}</DisplayName><PublisherDisplayName>AmeUI</PublisherDisplayName></Properties>\n</Package>\n"
            );
            write_relative(out, &format!("{app}.appxmanifest"), manifest.as_bytes())?;
            written.push(format!("{app}.wxs"));
            written.push(format!("{app}.appxmanifest"));
        }
        BundlePlatform::Linux => {
            let desktop = format!(
                "[Desktop Entry]\nType=Application\nName={}\nExec={app}\nIcon={app}\nCategories=Utility;\n",
                single_line(app_name)
            );
            write_relative(out, &format!("{app}.desktop"), desktop.as_bytes())?;
            let flatpak = format!(
                "{{\n  \"app-id\": {},\n  \"runtime\": \"org.freedesktop.Platform/x86_64/24.08\",\n  \"sdk\": \"org.freedesktop.Sdk/x86_64/24.08\",\n  \"command\": {},\n  \"finish-args\": [\"--share=ipc\", \"--socket=wayland\", \"--socket=x11\"],\n  \"modules\": []\n}}\n",
                quoted(bundle_id),
                quoted(&app)
            );
            write_relative(out, &format!("{app}.flatpak.json"), flatpak.as_bytes())?;
            written.push(format!("{app}.desktop"));
            written.push(format!("{app}.flatpak.json"));
        }
        BundlePlatform::Android => {
            let gradle = format!(
                "android {{\n    namespace = \"{}\"\n    defaultConfig {{\n        applicationId = \"{}\"\n        versionName = \"{}\"\n    }}\n}}\n",
                kotlin_escape(bundle_id),
                kotlin_escape(bundle_id),
                kotlin_escape(version)
            );
            write_relative(out, "build.gradle.kts", gradle.as_bytes())?;
            written.push("build.gradle.kts".to_string());
        }
        BundlePlatform::Ios => {
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleIdentifier</key>\n  <string>{bundle_id_xml}</string>\n  <key>CFBundleShortVersionString</key>\n  <string>{version_xml}</string>\n  <key>NSSupportsLiveActivities</key>\n  <true/>\n</dict>\n</plist>\n"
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
        let dir =
            std::env::temp_dir().join(format!("amec_bundle_plan_escape_{}", std::process::id()));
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
            std::fs::read_to_string(dir.join(format!("{}.desktop", sanitize_identifier(app))))
                .unwrap();
        assert!(desktop.contains("Name=A\"<&'"), "{desktop}");

        write_platform_manifests(&dir, BundlePlatform::Android, app, id, version, false).unwrap();
        let gradle = std::fs::read_to_string(dir.join("build.gradle.kts")).unwrap();
        assert!(gradle.contains("namespace = \"x\\\"<&\""), "{gradle}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&mac);
    }

    #[test]
    fn windows_upgrade_code_is_unique_and_kotlin_escapes_dollar() {
        let dir =
            std::env::temp_dir().join(format!("amec_bundle_plan_windows_{}", std::process::id()));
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
}
