//! Plugin manifest specification (`ameui.plugin.toml`) and merge/conflict
//! validation (#2664).
//!
//! Official and third-party AmeUI plugins declare the iOS permissions /
//! entitlements / URL schemes / background modes and Android permissions /
//! manifest components / Gradle dependencies they need. `amec bundle` and
//! `amec doctor` merge these declarations so app authors never hand-edit
//! `Info.plist` or `AndroidManifest.xml` for each plugin.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST_FILE_NAME: &str = "ameui.plugin.toml";

/// Errors produced while parsing or merging plugin manifests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginManifestError {
    Io(String),
    Parse { line: usize, message: String },
    Conflict(String),
}

impl std::fmt::Display for PluginManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(f, "plugin manifest I/O error: {message}"),
            Self::Parse { line, message } => {
                write!(f, "plugin manifest parse error at line {line}: {message}")
            }
            Self::Conflict(message) => write!(f, "plugin manifest conflict: {message}"),
        }
    }
}

impl std::error::Error for PluginManifestError {}

/// One plugin's declaration loaded from `ameui.plugin.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    pub ios: IosRequirements,
    pub android: AndroidRequirements,
    /// Directory containing the manifest file (base for bridge sources).
    pub root_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IosRequirements {
    pub permissions: Vec<String>,
    pub entitlements: Vec<String>,
    pub url_schemes: Vec<String>,
    pub background_modes: Vec<String>,
    pub swift_sources: Vec<String>,
    pub spm_dependencies: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AndroidRequirements {
    pub permissions: Vec<String>,
    pub manifest_components: Vec<String>,
    pub gradle_dependencies: Vec<String>,
    pub kotlin_sources: Vec<String>,
}

/// Merged requirements across every plugin linked into an app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergedPluginManifest {
    pub plugins: Vec<(String, String)>,
    pub ios: IosRequirements,
    pub android: AndroidRequirements,
}

impl MergedPluginManifest {
    /// Serializes the merged manifest as deterministic JSON.
    pub fn to_json(&self) -> Result<serde_json::Value, String> {
        let plugins: Vec<serde_json::Value> = self
            .plugins
            .iter()
            .map(|(name, version)| serde_json::json!({ "name": name, "version": version }))
            .collect();
        Ok(serde_json::json!({
            "plugins": plugins,
            "ios": {
                "permissions": self.ios.permissions,
                "entitlements": self.ios.entitlements,
                "url_schemes": self.ios.url_schemes,
                "background_modes": self.ios.background_modes,
                "swift_sources": self.ios.swift_sources,
                "spm_dependencies": self.ios.spm_dependencies,
            },
            "android": {
                "permissions": self.android.permissions,
                "manifest_components": self.android.manifest_components,
                "gradle_dependencies": self.android.gradle_dependencies,
                "kotlin_sources": self.android.kotlin_sources,
            }
        }))
    }

    /// Renders `Info.plist` XML entries for the merged iOS requirements.
    #[must_use]
    pub fn render_ios_info_plist_entries(&self) -> String {
        let mut out = String::new();
        for permission in &self.ios.permissions {
            let (key, description) = split_key_value(permission);
            out.push_str(&format!(
                "  <key>{}</key>\n  <string>{}</string>\n",
                xml_escape(&key),
                xml_escape(&description.unwrap_or_default())
            ));
        }
        if !self.ios.url_schemes.is_empty() {
            out.push_str("  <key>CFBundleURLTypes</key>\n  <array>\n    <dict>\n      <key>CFBundleURLSchemes</key>\n      <array>\n");
            for scheme in &self.ios.url_schemes {
                out.push_str(&format!(
                    "        <string>{}</string>\n",
                    xml_escape(scheme)
                ));
            }
            out.push_str("      </array>\n    </dict>\n  </array>\n");
        }
        if !self.ios.background_modes.is_empty() {
            out.push_str("  <key>UIBackgroundModes</key>\n  <array>\n");
            for mode in &self.ios.background_modes {
                out.push_str(&format!("    <string>{}</string>\n", xml_escape(mode)));
            }
            out.push_str("  </array>\n");
        }
        out
    }

    /// Renders the Android manifest `<uses-permission>` and component snippet.
    #[must_use]
    pub fn render_android_manifest_snippet(&self) -> String {
        let mut out = String::new();
        for permission in &self.android.permissions {
            out.push_str(&format!(
                "    <uses-permission android:name=\"{}\" />\n",
                xml_escape(permission)
            ));
        }
        for component in &self.android.manifest_components {
            let (kind, body) = split_key_value(component);
            let name = body.unwrap_or_default();
            let tag = match kind.as_str() {
                "service" => "service",
                "receiver" => "receiver",
                "provider" => "provider",
                _ => "activity",
            };
            out.push_str(&format!(
                "    <{tag} android:name=\"{}\" />\n",
                xml_escape(&name)
            ));
        }
        out
    }
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn split_key_value(entry: &str) -> (String, Option<String>) {
    if let Some((key, value)) = entry.split_once(':') {
        return (key.trim().to_string(), Some(value.trim().to_string()));
    }
    if let Some((key, value)) = entry.split_once('=') {
        return (key.trim().to_string(), Some(value.trim().to_string()));
    }
    (entry.trim().to_string(), None)
}

/// Parses a line-based `ameui.plugin.toml` manifest.
///
/// The supported TOML subset is `[plugin]`, `[ios]`, and `[android]` tables
/// with string or string-array values; comments start with `#`.
pub fn parse_manifest(source: &str) -> Result<PluginManifest, PluginManifestError> {
    let mut manifest = PluginManifest::default();
    let mut section = String::new();
    for (index, raw_line) in source.lines().enumerate() {
        let line_no = index + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            if !matches!(section.as_str(), "plugin" | "ios" | "android") {
                return Err(PluginManifestError::Parse {
                    line: line_no,
                    message: format!("unsupported table `[{section}]`"),
                });
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(PluginManifestError::Parse {
                line: line_no,
                message: "expected `key = value`".into(),
            });
        };
        let key = key.trim();
        let value = value.trim();
        if let Ok(list) = parse_string_array(value) {
            push_array_value(&mut manifest, &section, key, list, line_no)?;
        } else if let Some(text) = parse_string(value) {
            match (section.as_str(), key) {
                ("plugin", "name") => manifest.name = text,
                ("plugin", "version") => manifest.version = text,
                _ => {
                    return Err(PluginManifestError::Parse {
                        line: line_no,
                        message: format!("`{key}` in [{section}] must be an array of strings"),
                    });
                }
            }
        } else {
            return Err(PluginManifestError::Parse {
                line: line_no,
                message: format!("invalid value for `{key}`"),
            });
        }
    }
    if manifest.name.trim().is_empty() {
        return Err(PluginManifestError::Parse {
            line: 1,
            message: "[plugin].name is required".into(),
        });
    }
    if manifest.version.trim().is_empty() {
        return Err(PluginManifestError::Parse {
            line: 1,
            message: "[plugin].version is required".into(),
        });
    }
    Ok(manifest)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_string(value: &str) -> Option<String> {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        Some(value[1..value.len() - 1].to_string())
    } else {
        None
    }
}

fn parse_string_array(value: &str) -> Result<Vec<String>, ()> {
    let value = value.trim();
    if !(value.starts_with('[') && value.ends_with(']')) {
        return Err(());
    }
    let inner = value[1..value.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => {
                if in_string {
                    items.push(std::mem::take(&mut current));
                    in_string = false;
                } else {
                    in_string = true;
                }
            }
            ',' if !in_string => {}
            ch if in_string => current.push(ch),
            ch if ch.is_whitespace() => {}
            _ => return Err(()),
        }
    }
    if in_string || !current.is_empty() {
        return Err(());
    }
    Ok(items)
}

fn push_array_value(
    manifest: &mut PluginManifest,
    section: &str,
    key: &str,
    values: Vec<String>,
    line: usize,
) -> Result<(), PluginManifestError> {
    let target = match (section, key) {
        ("ios", "permissions") => &mut manifest.ios.permissions,
        ("ios", "entitlements") => &mut manifest.ios.entitlements,
        ("ios", "url_schemes") => &mut manifest.ios.url_schemes,
        ("ios", "background_modes") => &mut manifest.ios.background_modes,
        ("ios", "swift_sources") => &mut manifest.ios.swift_sources,
        ("ios", "spm_dependencies") => &mut manifest.ios.spm_dependencies,
        ("android", "permissions") => &mut manifest.android.permissions,
        ("android", "manifest_components") => &mut manifest.android.manifest_components,
        ("android", "gradle_dependencies") => &mut manifest.android.gradle_dependencies,
        ("android", "kotlin_sources") => &mut manifest.android.kotlin_sources,
        _ => {
            return Err(PluginManifestError::Parse {
                line,
                message: format!("unknown key `{key}` in [{section}]"),
            });
        }
    };
    *target = values;
    Ok(())
}

/// Loads a manifest from disk.
pub fn load_manifest(path: &Path) -> Result<PluginManifest, PluginManifestError> {
    let source = crate::io_guard::read_text_bounded(path, crate::io_guard::MAX_TEXT_BYTES)
        .map_err(PluginManifestError::Io)?;
    let mut manifest = parse_manifest(&source)?;
    manifest.root_dir = path.parent().map(Path::to_path_buf);
    Ok(manifest)
}

fn resolve_manifest_path(dir: &Path, entry: &str) -> Result<PathBuf, PluginManifestError> {
    let relative = Path::new(entry);
    let escapes = relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        });
    if escapes {
        return Err(PluginManifestError::Io(format!(
            "plugin manifest path `{entry}` must stay within the source directory"
        )));
    }
    let path = dir.join(relative);
    if let (Ok(canonical_dir), Ok(canonical_path)) =
        (fs::canonicalize(dir), fs::canonicalize(&path))
        && !canonical_path.starts_with(&canonical_dir)
    {
        return Err(PluginManifestError::Io(format!(
            "plugin manifest path `{entry}` escapes the source directory"
        )));
    }
    Ok(path)
}

/// Discovers `<source_dir>/<file>.plugins` entries and any sibling
/// `ameui.plugin.toml` manifests.
///
/// The plugin list file contains one manifest path per line (`#` comments
/// allowed), relative to the `.ame` source directory.
pub fn load_plugin_manifests_for_source(
    source_path: &str,
) -> Result<Vec<PluginManifest>, PluginManifestError> {
    let source = Path::new(source_path);
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let mut manifests = Vec::new();
    let list_file = dir.join("plugins.txt");
    if list_file.exists() {
        let source =
            crate::io_guard::read_text_bounded(&list_file, crate::io_guard::MAX_TEXT_BYTES)
                .map_err(PluginManifestError::Io)?;
        for line in source.lines() {
            let entry = line.split('#').next().unwrap_or("").trim();
            if entry.is_empty() {
                continue;
            }
            let path = resolve_manifest_path(dir, entry)?;
            manifests.push(load_manifest(&path)?);
        }
    } else if dir.join(MANIFEST_FILE_NAME).exists() {
        manifests.push(load_manifest(&dir.join(MANIFEST_FILE_NAME))?);
    }
    Ok(manifests)
}

/// Merges manifests, rejecting dependency / entitlement conflicts.
pub fn merge_manifests(
    manifests: &[PluginManifest],
) -> Result<MergedPluginManifest, PluginManifestError> {
    let mut merged = MergedPluginManifest::default();
    let mut plugin_versions: BTreeMap<String, String> = BTreeMap::new();
    for manifest in manifests {
        if let Some(existing) = plugin_versions.get(&manifest.name) {
            if existing != &manifest.version {
                return Err(PluginManifestError::Conflict(format!(
                    "plugin `{}` requested at both {existing} and {}",
                    manifest.name, manifest.version
                )));
            }
        } else {
            plugin_versions.insert(manifest.name.clone(), manifest.version.clone());
            merged
                .plugins
                .push((manifest.name.clone(), manifest.version.clone()));
        }
        merge_keyed_list(
            &format!("{}.ios.permissions", manifest.name),
            &manifest.ios.permissions,
            &mut merged.ios.permissions,
        )?;
        merge_keyed_list(
            &format!("{}.ios.entitlements", manifest.name),
            &manifest.ios.entitlements,
            &mut merged.ios.entitlements,
        )?;
        merge_list(
            &format!("{}.ios.url_schemes", manifest.name),
            &manifest.ios.url_schemes,
            &mut merged.ios.url_schemes,
        )?;
        merge_list(
            &format!("{}.ios.background_modes", manifest.name),
            &manifest.ios.background_modes,
            &mut merged.ios.background_modes,
        )?;
        merge_list(
            &format!("{}.ios.swift_sources", manifest.name),
            &manifest.ios.swift_sources,
            &mut merged.ios.swift_sources,
        )?;
        merge_keyed_list(
            &format!("{}.ios.spm_dependencies", manifest.name),
            &manifest.ios.spm_dependencies,
            &mut merged.ios.spm_dependencies,
        )?;
        merge_list(
            &format!("{}.android.permissions", manifest.name),
            &manifest.android.permissions,
            &mut merged.android.permissions,
        )?;
        merge_keyed_list(
            &format!("{}.android.manifest_components", manifest.name),
            &manifest.android.manifest_components,
            &mut merged.android.manifest_components,
        )?;
        merge_keyed_list(
            &format!("{}.android.gradle_dependencies", manifest.name),
            &manifest.android.gradle_dependencies,
            &mut merged.android.gradle_dependencies,
        )?;
        merge_list(
            &format!("{}.android.kotlin_sources", manifest.name),
            &manifest.android.kotlin_sources,
            &mut merged.android.kotlin_sources,
        )?;
    }
    merged.plugins.sort();
    Ok(merged)
}

fn merge_list(
    label: &str,
    incoming: &[String],
    target: &mut Vec<String>,
) -> Result<(), PluginManifestError> {
    for item in incoming {
        if !target.contains(item) {
            target.push(item.clone());
        }
    }
    // `label` is only used in error messages for keyed lists; keep the
    // signature uniform.
    let _ = label;
    Ok(())
}

fn merge_keyed_list(
    label: &str,
    incoming: &[String],
    target: &mut Vec<String>,
) -> Result<(), PluginManifestError> {
    for item in incoming {
        let (key, value) = split_key_value(item);
        let mut conflict = false;
        for existing in target.iter() {
            let (existing_key, existing_value) = split_key_value(existing);
            if existing_key == key && existing_value != value {
                conflict = true;
                break;
            }
        }
        if conflict {
            return Err(PluginManifestError::Conflict(format!(
                "{label}: `{key}` declared with conflicting values"
            )));
        }
        if !target.contains(item) {
            target.push(item.clone());
        }
    }
    Ok(())
}

/// Validates a manifest file's contents without writing anything.
pub fn validate_manifest_file(path: &Path) -> Result<PluginManifest, String> {
    load_manifest(path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMART_HOME_TOML: &str = r#"
# Smart home plugin manifest
[plugin]
name = "ameui-smarthome"
version = "0.1.0"

[ios]
permissions = ["NSHomeKitUsageDescription: Access your home"]
entitlements = ["com.apple.developer.homekit=true"]
url_schemes = ["ameui-smarthome"]
background_modes = ["fetch"]
swift_sources = ["Bridges/SmartHome.swift"]
spm_dependencies = ["https://example.com/matter@1.0.0"]

[android]
permissions = ["android.permission.INTERNET"]
manifest_components = ["service:com.example.SmartHomeService"]
gradle_dependencies = ["implementation com.example:matter:1.0.0"]
kotlin_sources = ["Bridges/SmartHome.kt"]
"#;

    #[test]
    fn parses_and_renders_plugin_manifest() {
        let manifest = parse_manifest(SMART_HOME_TOML).unwrap();
        assert_eq!(manifest.name, "ameui-smarthome");
        assert_eq!(manifest.version, "0.1.0");
        assert_eq!(manifest.ios.permissions.len(), 1);
        assert_eq!(
            manifest.ios.entitlements[0],
            "com.apple.developer.homekit=true"
        );
        assert_eq!(
            manifest.android.manifest_components[0],
            "service:com.example.SmartHomeService"
        );

        let merged = merge_manifests(&[manifest]).unwrap();
        let plist = merged.render_ios_info_plist_entries();
        assert!(plist.contains("<key>NSHomeKitUsageDescription</key>"));
        assert!(!plist.contains("NSPluginUsageDescriptions"));
        assert!(plist.contains("<string>ameui-smarthome</string>"));
        assert!(plist.contains("<array>"));
        let android = merged.render_android_manifest_snippet();
        assert!(android.contains("uses-permission android:name=\"android.permission.INTERNET\""));
        assert!(android.contains("<service android:name=\"com.example.SmartHomeService\" />"));
        let json = merged.to_json().unwrap();
        assert_eq!(json["plugins"][0]["name"], "ameui-smarthome");
    }

    #[test]
    fn rejects_malformed_manifest() {
        let err =
            parse_manifest("[plugin]\nname = \"x\"\nversion = \"1\"\n[ios]\nunknown = [\"a\"]\n")
                .unwrap_err();
        assert!(matches!(err, PluginManifestError::Parse { .. }));
        assert!(parse_manifest("[plugin]\nname = \"x\"\n").is_err());
        assert!(parse_manifest("[plugin]\nname = \"x\"\nversion = \"1\"\n[bad]\n").is_err());
        assert!(parse_manifest("[plugin]\nname = unquoted\nversion = \"1\"\n").is_err());
    }

    #[test]
    fn rejects_plugin_path_traversal_and_absolute_paths() {
        let base =
            std::env::temp_dir().join(format!("ameui-plugin-manifest-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join("src");
        fs::create_dir_all(&dir).unwrap();
        let source_path = dir.join("app.ame");
        fs::write(&source_path, "app A {}").unwrap();
        fs::write(
            base.join("outside.toml"),
            "[plugin]\nname = \"outside\"\nversion = \"1.0\"\n",
        )
        .unwrap();

        fs::write(dir.join("plugins.txt"), "../outside.toml\n").unwrap();
        assert!(load_plugin_manifests_for_source(source_path.to_str().unwrap()).is_err());

        let absolute = base.join("outside.toml");
        fs::write(dir.join("plugins.txt"), format!("{}\n", absolute.display())).unwrap();
        assert!(load_plugin_manifests_for_source(source_path.to_str().unwrap()).is_err());

        let nested = dir.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            nested.join("ameui.plugin.toml"),
            "[plugin]\nname = \"nested\"\nversion = \"1.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("plugins.txt"), "nested/ameui.plugin.toml\n").unwrap();
        let manifests = load_plugin_manifests_for_source(source_path.to_str().unwrap()).unwrap();
        assert_eq!(manifests.len(), 1);
        assert_eq!(manifests[0].name, "nested");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn deduplicates_and_detects_conflicts_on_merge() {
        let a = parse_manifest(
            "[plugin]\nname = \"a\"\nversion = \"1.0\"\n[android]\ngradle_dependencies = [\"implementation com.example:lib:1.0\"]\n",
        )
        .unwrap();
        let same = parse_manifest(
            "[plugin]\nname = \"a\"\nversion = \"1.0\"\n[android]\ngradle_dependencies = [\"implementation com.example:lib:1.0\"]\n",
        )
        .unwrap();
        let merged = merge_manifests(&[a.clone(), same]).unwrap();
        assert_eq!(merged.plugins, vec![("a".to_string(), "1.0".to_string())]);
        assert_eq!(merged.android.gradle_dependencies.len(), 1);

        let conflicting = parse_manifest(
            "[plugin]\nname = \"b\"\nversion = \"1.0\"\n[android]\ngradle_dependencies = [\"implementation com.example:lib:2.0\"]\n",
        )
        .unwrap();
        let err = merge_manifests(&[a, conflicting]).unwrap_err();
        assert!(matches!(err, PluginManifestError::Conflict(_)));

        let different_version =
            parse_manifest("[plugin]\nname = \"a\"\nversion = \"2.0\"\n").unwrap();
        assert!(matches!(
            merge_manifests(&[
                parse_manifest("[plugin]\nname = \"a\"\nversion = \"1.0\"\n").unwrap(),
                different_version
            ]),
            Err(PluginManifestError::Conflict(_))
        ));
    }

    #[test]
    fn conflicting_ios_permission_descriptions_are_rejected() {
        let a = parse_manifest(
            "[plugin]\nname = \"cam\"\nversion = \"1.0\"\n[ios]\npermissions = [\"NSCameraUsageDescription: Take photos\"]\n",
        )
        .unwrap();
        let b = parse_manifest(
            "[plugin]\nname = \"vid\"\nversion = \"1.0\"\n[ios]\npermissions = [\"NSCameraUsageDescription: Record video\"]\n",
        )
        .unwrap();
        let err = merge_manifests(&[a, b]).unwrap_err();
        assert!(matches!(err, PluginManifestError::Conflict(_)));
        assert!(
            err.to_string().contains("NSCameraUsageDescription"),
            "{err}"
        );
    }
}
